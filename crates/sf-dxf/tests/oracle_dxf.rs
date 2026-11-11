#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Differential test (F9, step 5): the files the old program wrote, byte for byte.
//!
//! 23 documents made entity by entity (every kind, text of every alignment, layers, rounding,
//! nothing at all), 495 faces of the 63 shapes of the sheet tests flattened (93 of them not flat,
//! and the old words for it), and the 77 sketches of the example documents.

use std::path::{Path, PathBuf};

use serde_json::Value;
use sf_dxf::{DxfDocument, face_document, sketch_document};
use sf_kernel::Shape;
use sf_sketch::Sketch;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn read(name: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(root().join("oracle").join(name)).unwrap())
        .unwrap()
}

fn pt(v: &Value) -> [f64; 2] {
    [v[0].as_f64().unwrap(), v[1].as_f64().unwrap()]
}

static LONG_WAY: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The ARC entities of a file, each as its (code, number) pairs.
fn arcs_of(text: &str) -> Vec<Vec<(i32, f64)>> {
    let lines: Vec<&str> = text.lines().collect();
    let pairs: Vec<(i32, &str)> = lines
        .chunks(2)
        .map(|c| (c[0].trim().parse().unwrap(), c[1]))
        .collect();
    let mut arcs: Vec<Vec<(i32, f64)>> = Vec::new();
    let mut current: Option<Vec<(i32, f64)>> = None;
    for (code, v) in &pairs {
        if *code == 0 {
            if let Some(a) = current.take() {
                arcs.push(a);
            }
            if *v == "ARC" {
                current = Some(Vec::new());
            }
        } else if let (Some(a), Ok(x)) = (current.as_mut(), v.parse::<f64>()) {
            a.push((*code, x));
        }
    }
    if let Some(a) = current.take() {
        arcs.push(a);
    }
    arcs
}

/// The arcs of a file by where they are and which two angles end them, in whichever order.
fn arc_ends(text: &str) -> Vec<String> {
    let mut out: Vec<String> = arcs_of(text)
        .iter()
        .map(|a| {
            let get = |code: i32| a.iter().find(|(c, _)| *c == code).unwrap().1;
            let (lo, hi) = (get(50).min(get(51)), get(50).max(get(51)));
            format!(
                "{:.4} {:.4} {:.4} {lo:.4} {hi:.4}",
                get(10),
                get(20),
                get(40)
            )
        })
        .collect();
    out.sort();
    out
}

/// Whether the middle of every arc in a file, run anticlockwise from its start to its end as a
/// reader does, lies on the outline of the face it was made from. The plane is the face's own, with its origin
/// at the middle of the face, as the writer puts it.
fn arcs_lie_on(face: &Shape, text: &str) -> bool {
    let p = face.face_plane().unwrap().unwrap();
    let plane = sf_sketch::Plane::new(p.origin, p.normal, p.xdir, "Face").unwrap();
    let [u, v] = plane.to_2d(face.centre().unwrap());
    let plane = sf_sketch::Plane::new(plane.to_3d(u, v), plane.normal, plane.xdir, "Face").unwrap();
    let arcs = arcs_of(text);
    let edges = face.edges().unwrap();
    arcs.iter().all(|a| {
        let get = |code: i32| a.iter().find(|(c, _)| *c == code).unwrap().1;
        let (a0, a1) = (get(50), get(51));
        let mid = (a0 + (a1 - a0).rem_euclid(360.0) / 2.0).to_radians();
        let at = plane.to_3d(get(10) + get(40) * mid.cos(), get(20) + get(40) * mid.sin());
        edges.iter().any(|e| e.distance_to(at).unwrap() < 1e-4)
    })
}

/// What the old file holds, or its error, against what this one gives.
fn same(
    got: Result<DxfDocument, String>,
    want: &Value,
    at: &str,
    wrong: &mut Vec<String>,
    face: Option<&Shape>,
) {
    match (got, want.get("text"), want.get("error")) {
        (Ok(d), Some(t), _) => {
            let text = d.file_text();
            // the old program wrote a negative zero where noise had a minus sign; this one does not
            let t = t
                .as_str()
                .unwrap()
                .replace("-0.000000\r\n", "0.000000\r\n")
                .replace("\r\n50\r\n360.000000\r\n", "\r\n50\r\n0.000000\r\n")
                .replace("\r\n51\r\n360.000000\r\n", "\r\n51\r\n0.000000\r\n");
            if text != t {
                if let Some(face) = face
                    && arcs_lie_on(face, &text)
                    && (!arcs_lie_on(face, &t) || arc_ends(&text) == arc_ends(&t))
                {
                    // the old file runs an arc the long way round the circle, so the middle of
                    // it is off the face; this one is on it
                    LONG_WAY.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    return;
                }
                let t = t.as_str();
                let at_byte = text
                    .bytes()
                    .zip(t.bytes())
                    .position(|(a, b)| a != b)
                    .unwrap_or(text.len().min(t.len()));
                wrong.push(format!(
                    "{at}: differs from byte {at_byte} ({} against {} bytes): {:?} vs {:?}",
                    text.len(),
                    t.len(),
                    &text[at_byte.saturating_sub(30)..(at_byte + 30).min(text.len())],
                    &t[at_byte.saturating_sub(30)..(at_byte + 30).min(t.len())]
                ));
            }
        }
        (Err(e), _, Some(w)) => {
            if e != w.as_str().unwrap() {
                wrong.push(format!("{at}: error {e:?} vs {w}"));
            }
        }
        (Ok(_), _, Some(w)) => wrong.push(format!("{at}: should have failed with {w}")),
        (Err(e), _, _) => wrong.push(format!("{at}: failed with {e}")),
        (Ok(_), None, None) => wrong.push(format!("{at}: the fixture has neither text nor error")),
    }
}

#[test]
fn documents_are_written_as_the_python_app_wrote_them() {
    let fx = read("dxf.json");
    let docs = fx["documents"].as_object().unwrap();
    assert_eq!(
        docs.len(),
        23,
        "the fixture changed size: read why before changing this"
    );
    let mut wrong = Vec::new();
    for (name, case) in docs {
        let mut d = DxfDocument::new();
        for op in case["ops"].as_array().unwrap() {
            let s = |i: usize| op[i].as_str().unwrap_or("0");
            match op[0].as_str().unwrap() {
                "line" => d.line(pt(&op[1]), pt(&op[2]), s(3)),
                "circle" => d.circle(pt(&op[1]), op[2].as_f64().unwrap(), s(3)),
                "arc" => d.arc(
                    pt(&op[1]),
                    op[2].as_f64().unwrap(),
                    op[3].as_f64().unwrap(),
                    op[4].as_f64().unwrap(),
                    s(5),
                ),
                "polyline" => {
                    let pts: Vec<[f64; 2]> = op[1].as_array().unwrap().iter().map(pt).collect();
                    d.polyline(&pts, op[2].as_bool().unwrap(), s(3));
                }
                "text" => d.text(
                    pt(&op[1]),
                    op[2].as_f64().unwrap(),
                    op[3].as_str().unwrap_or(""),
                    s(4),
                    s(5),
                ),
                other => panic!("{other}"),
            }
        }
        // the old render has `\n` line ends and the file has `\r\n`
        let want =
            serde_json::json!({"text": case["text"].as_str().unwrap().replace('\n', "\r\n")});
        same(Ok(d), &want, name, &mut wrong, None);
    }
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn faces_are_flattened_as_the_python_app_flattened_them() {
    sf_kernel::init();
    let sheets = read("sheets.json");
    let fx = read("dxf.json");
    let faces = fx["faces"].as_object().unwrap();
    assert_eq!(
        faces.len(),
        495,
        "the fixture changed size: read why before changing this"
    );
    let (mut wrong, mut written) = (Vec::new(), 0);
    for (name, brep) in sheets["shapes"].as_object().unwrap() {
        let shape = Shape::from_brep(brep.as_str().unwrap()).unwrap();
        for (i, face) in shape.faces().unwrap().iter().take(10).enumerate() {
            let key = format!("{name}#{i}");
            let want = &faces[&key];
            written += usize::from(want.get("text").is_some());
            same(face_document(face), want, &key, &mut wrong, Some(face));
        }
    }
    assert!(written >= 350, "{written} faces written");
    let long_way = LONG_WAY.load(std::sync::atomic::Ordering::Relaxed);
    println!("{long_way} faces where the arcs are written the other way round");
    assert_eq!(long_way, 34);
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(10)].join("\n")
    );
}

#[test]
fn sketches_are_written_as_the_python_app_wrote_them() {
    let fx = read("dxf.json");
    let sketches = fx["sketches"].as_object().unwrap();
    assert_eq!(
        sketches.len(),
        77,
        "the fixture changed size: read why before changing this"
    );
    let mut wrong = Vec::new();
    for (name, case) in sketches {
        let sketch = Sketch::from_json(&case["sketch"]).unwrap();
        same(sketch_document(&sketch), case, name, &mut wrong, None);
    }
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(10)].join("\n")
    );
}
