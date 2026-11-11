#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Differential test (F9, step 1): the CAM sheet as a document, against the Python reference.
//!
//! 21 documents (the example nest, and made-up ones that are old, odd or incomplete) are read
//! and written back as the old program wrote them; the sheet and the tool are worked out as
//! numbers (an expression over the parameters, or the stand-in size when it does not evaluate);
//! tools and parts are labelled; and `%.3g` is checked on a range of numbers.

mod common;

use common::{first_difference, fixture};
use serde_json::{Map, Value, json};
use sf_cam::{Cam, g3, scope_of};

const TOL: f64 = 1e-9;

/// The old program wrote the kind of surface in OpenCASCADE's own words; here they are plain.
fn plain_words(want: &mut Value) {
    for p in want["model"]["parts"].as_array_mut().unwrap() {
        if let Some(g) = p["cut_face"]["ref"].get_mut("geom")
            && let Some(text) = g.as_str()
        {
            *g = json!(sf_naming::normalise_geom(text));
        }
    }
}

#[test]
fn every_document_reads_and_writes_and_evaluates_as_the_python_app_did() {
    let fx = fixture();
    let docs = fx["documents"].as_object().unwrap();
    assert_eq!(
        docs.len(),
        21,
        "the fixture changed size: read why before changing this"
    );
    let mut wrong = Vec::new();
    for (name, d) in docs {
        let model: Map<String, Value> = d["input"].as_object().unwrap().clone();
        let cam = Cam::from_model(&model);
        let scope = scope_of(&model);
        let mut written = Map::new();
        cam.write_into(&mut written);
        let stock = cam.stock(&scope);
        let tool = cam.tool(&scope);
        let got = json!({
            "model": Value::Object(written),
            "stock": {"width": stock.width, "height": stock.height, "thickness": stock.thickness,
                      "margin": stock.margin, "inner": [stock.inner().0, stock.inner().1, stock.inner().2, stock.inner().3]},
            "tool": {"diameter": tool.diameter, "radius": tool.radius(), "plunge": tool.plunge,
                     "name": tool.name, "label": tool.label()},
            "leads": cam.leads(&scope),
            "labels": cam.parts.iter().map(sf_cam::PlacedPart::label).collect::<Vec<_>>(),
            "active": cam.active().iter().map(|p| p.id).collect::<Vec<_>>(),
        });
        let mut want = d["read_back"].clone();
        plain_words(&mut want);
        if let Some(diff) = first_difference(&got, &want, "doc", TOL) {
            wrong.push(format!("{name}: {diff}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn numbers_are_written_with_three_significant_digits_as_in_python() {
    for c in fixture()["g3"].as_array().unwrap() {
        let x = c["x"].as_f64().unwrap();
        assert_eq!(g3(x), c["text"].as_str().unwrap(), "{x}");
    }
}
