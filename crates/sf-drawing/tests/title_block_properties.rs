#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A title block field `Model.<name>` shows the part's own properties worked out: typed numbers
//! with their unit, expressions over parameters and the model's mass, text templates. The box is
//! 20 x 10 x 5 = 1000 mm³ = 1 cm³; at 8 g/cm³ that is 8 g = 0.008 kg (worked out here).

use serde_json::json;
use sf_core::model::{DocKind, Document};
use sf_core::properties::{Properties, Property};
use sf_drawing::model_properties;

#[test]
fn computed_and_typed_properties_reach_the_title_block() {
    sf_kernel::init();
    let b = sf_kernel::box_shape(20.0, 10.0, 5.0, [0.0; 3], false).unwrap();
    let mut doc = Document::new(DocKind::Part);
    doc.model.insert("density".into(), json!(8.0));
    doc.model.insert(
        "parameters".into(),
        json!([{"name": "length", "expression": "120"}]),
    );
    let mut p = Properties::of_document(&doc);
    p.set(Property::text("PartNumber", "BR-7")).unwrap();
    p.set(Property::text("Revision", "C")).unwrap();
    p.set(Property::text("Code", "").with_expression("{PartNumber}-{Revision}"))
        .unwrap();
    p.set(Property::number("Cost", "", "EUR").with_expression("Mass * 1000"))
        .unwrap();
    p.set(Property::number("Cut", "", "cm").with_expression("length"))
        .unwrap();
    p.set(Property::date("Due", "2026-12-24")).unwrap();
    p.set(Property::yes_no("Painted", true)).unwrap();
    p.write_to(&mut doc.model);

    let out = model_properties(
        std::path::Path::new("/x/Bracket.sforge"),
        Some(&b),
        Some(&doc),
    );
    assert_eq!(out["Model.PartNumber"], "BR-7");
    assert_eq!(out["Model.Code"], "BR-7-C");
    // 0.008 kg x 1000 = 8
    assert_eq!(out["Model.Cost"], "8 EUR");
    // 120 mm = 12 cm
    assert_eq!(out["Model.Cut"], "12 cm");
    assert_eq!(out["Model.Due"], "2026-12-24");
    assert_eq!(out["Model.Painted"], "Yes");
    // the model's own mass line is still there
    assert_eq!(out["Model.Mass"], "8.0 g");

    // a parameter change reaches the field without anybody touching the properties
    doc.model.insert(
        "parameters".into(),
        json!([{"name": "length", "expression": "250"}]),
    );
    let out = model_properties(
        std::path::Path::new("/x/Bracket.sforge"),
        Some(&b),
        Some(&doc),
    );
    assert_eq!(out["Model.Cut"], "25 cm");
}
