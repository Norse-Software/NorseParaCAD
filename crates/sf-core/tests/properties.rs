#![allow(clippy::unwrap_used, clippy::expect_used, clippy::approx_constant)]
//! Document and custom properties: types, units, expressions, the file format and old files.
//! Expected values are worked out here by hand, not by the code under test.

use serde_json::{Map, Value, json};
use sf_core::model::{DocKind, Document};
use sf_core::params::ParameterTable;
use sf_core::properties::{Measures, Properties, Property, PropertyType};

fn model(v: Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap()
}

#[test]
fn an_old_file_reads_every_property_as_text() {
    // what a part saved before December 2026 holds: plain texts, a number written as a number
    let m = model(json!({
        "material": "Steel",
        "properties": {"Title": "Bracket", "PartNumber": "BR-1", "Supplier": "Acme AS", "Qty": 4}
    }));
    let p = Properties::from_model(&m);
    assert_eq!(p.names(), ["Title", "PartNumber", "Supplier", "Qty"]);
    for n in p.names() {
        assert_eq!(p.property(&n).unwrap().kind, PropertyType::Text);
    }
    assert_eq!(p.text("Supplier"), "Acme AS");
    assert_eq!(p.text("Qty"), "4");
    // standard ones that were never set are there, empty; Material comes from the model
    assert_eq!(p.text("Revision"), "");
    assert_eq!(p.text("Material"), "Steel");
    assert!(p.get("Material").unwrap().from_model);
    assert!(p.get("Nothing").is_none());
    // writing back without a change gives the same model: no property_defs appears
    let mut back = m.clone();
    p.write_to(&mut back);
    assert_eq!(back.get("property_defs"), None);
    assert_eq!(back["properties"]["Supplier"], json!("Acme AS"));
}

#[test]
fn every_unit_converts_to_its_base_by_the_factor_of_its_definition() {
    // (text, unit the property is kept in, expected base value): each factor from the definition
    // of the unit, not from the table under test: 1 lb = 0.45359237 kg exactly, 1 in = 25.4 mm,
    // 1 ft = 12 in, 1 l = 1 dm3 = 1e6 mm3, 1 in3 = 25.4^3 mm3
    let cases = [
        ("2 lb", "lb", 0.907_184_74),
        ("3 t", "t", 3000.0),
        ("1 ft", "ft", 304.8),
        ("2 l", "l", 2.0e6),
        ("1 in3", "in3", 16_387.064),
        ("2 in2", "in2", 1290.32),
    ];
    for (text, unit, base) in cases {
        let mut p = Properties::default();
        p.set(Property::number("X", text, unit)).unwrap();
        let got = p.get("X").unwrap().base.unwrap();
        assert!(
            (got - base).abs() <= base.abs() * 1e-9,
            "{text}: base {got}, wanted {base}"
        );
    }
}

#[test]
fn a_number_with_a_unit_converts_and_survives_the_file() {
    let mut p = Properties::default();
    p.set(Property::number("Weight", "500 g", "kg")).unwrap();
    // 500 g is half a kilogram
    let v = p.get("Weight").unwrap();
    assert_eq!(v.number, Some(0.5));
    assert_eq!(v.text, "0.5 kg");
    p.set(Property::number("Cost", "12,50", "EUR")).unwrap();
    assert_eq!(p.text("Cost"), "12.5 EUR");
    p.set(Property::number("Length", "2", "in")).unwrap();
    // two inches are 50.8 mm: the base an expression sees
    assert_eq!(p.get("Length").unwrap().base, Some(50.8));

    let mut m = Map::new();
    p.write_to(&mut m);
    assert_eq!(m["properties"]["Weight"], json!("0.5 kg"));
    assert_eq!(
        m["property_defs"]["Weight"],
        json!({"type": "number", "unit": "kg"})
    );
    let again = Properties::from_model(&m);
    assert_eq!(again.get("Weight").unwrap().number, Some(0.5));
    assert_eq!(again.get("Length").unwrap().base, Some(50.8));
    assert_eq!(again.property("Cost").unwrap().kind, PropertyType::Number);
}

#[test]
fn wrong_values_are_refused() {
    let mut p = Properties::default();
    assert!(p.set(Property::number("N", "abc", "")).is_err());
    assert!(p.set(Property::date("Due", "2026-02-30")).is_err());
    assert!(
        p.set(Property::new("Ok", PropertyType::YesNo, "maybe"))
            .is_err()
    );
    assert!(p.set(Property::text("1st", "x")).is_err());
    assert!(p.set(Property::text("a b", "x")).is_err());
    let mut t = Property::text("Unit", "x");
    t.unit = "kg".into();
    assert!(p.set(t).is_err());
    assert!(
        p.set(Property::date("Due", "").with_expression("1"))
            .is_err()
    );
    assert!(p.is_empty());
    p.set(Property::date("Due", "2024-02-29")).unwrap();
    p.set(Property::new("Bought", PropertyType::YesNo, "true"))
        .unwrap();
    assert_eq!(p.text("Due"), "2024-02-29");
    assert_eq!(p.text("Bought"), "Yes");
}

#[test]
fn expressions_read_parameters_properties_and_the_model() {
    let mut table = ParameterTable::new();
    table.add("width", "40", "mm", "").unwrap();
    table.add("depth", "25", "mm", "").unwrap();
    let mut p = Properties::default()
        .with_parameters(&table)
        .with_measures(Measures {
            mass_kg: Some(0.785),
            volume_mm3: Some(100_000.0),
            area_mm2: Some(14_000.0),
        });
    // a length in cm from parameters: 40 + 25 = 65 mm = 6.5 cm
    p.set(Property::number("Outline", "", "cm").with_expression("width + depth"))
        .unwrap();
    assert_eq!(p.get("Outline").unwrap().number, Some(6.5));
    assert_eq!(p.text("Outline"), "6.5 cm");
    // mass from the model, in grams
    p.set(Property::number("Grams", "", "g").with_expression("Mass"))
        .unwrap();
    assert_eq!(p.text("Grams"), "785 g");
    // the standard Mass, not set, is the model's
    assert_eq!(p.text("Mass"), "0.785 kg");
    // a property reading another one: price per kg times the mass
    p.set(Property::number("PricePerKg", "4", "EUR")).unwrap();
    p.set(Property::number("Cost", "", "EUR").with_expression("PricePerKg * Mass"))
        .unwrap();
    // 4 x 0.785 = 3.14
    assert_eq!(p.get("Cost").unwrap().number, Some(3.14));
    // volume in litres: 100 000 mm³ = 0.1 l
    p.set(Property::number("Litres", "", "l").with_expression("Volume"))
        .unwrap();
    assert_eq!(p.text("Litres"), "0.1 l");
    // yes/no from a comparison
    p.set(Property::new("Heavy", PropertyType::YesNo, "").with_expression("Mass > 1"))
        .unwrap();
    assert_eq!(p.text("Heavy"), "No");
    // a text template
    p.set(Property::text("PartNumber", "BR")).unwrap();
    p.set(Property::text("Revision", "C")).unwrap();
    p.set(Property::text("Code", "").with_expression("{PartNumber}-{width}-{Revision}"))
        .unwrap();
    assert_eq!(p.text("Code"), "BR-40-C");
    assert_eq!(
        p.resolve("{PartNumber} rev {Revision}").unwrap(),
        "BR rev C"
    );
    assert_eq!(p.resolve("width * depth").unwrap(), "1000");
    assert_eq!(p.resolve("{width / 3}").unwrap(), "13.3333");

    // the file keeps the expression and the last result
    let mut m = Map::new();
    p.write_to(&mut m);
    assert_eq!(m["properties"]["Cost"], json!("3.14 EUR"));
    assert_eq!(
        m["property_defs"]["Cost"]["expression"],
        json!("PricePerKg * Mass")
    );
    assert_eq!(m["property_defs"].get("PartNumber"), None);
    let again = Properties::from_model(&m).with_parameters(&table);
    assert_eq!(
        again.property("Code").unwrap().expression,
        "{PartNumber}-{width}-{Revision}"
    );
    assert_eq!(again.text("Code"), "BR-40-C");
}

#[test]
fn a_loop_is_refused_and_the_old_value_kept() {
    let mut p = Properties::default();
    p.set(Property::number("A", "2", "")).unwrap();
    p.set(Property::number("B", "", "").with_expression("A * 3"))
        .unwrap();
    assert_eq!(p.text("B"), "6");
    let e = p
        .set(Property::number("A", "", "").with_expression("B + 1"))
        .unwrap_err();
    assert!(e.0.contains("refers to itself"), "{e}");
    assert_eq!(p.property("A").unwrap().value, "2");
    assert_eq!(p.text("B"), "6");
}

#[test]
fn following_a_parameter_change() {
    let mut doc = Document::new(DocKind::Part);
    let mut table = ParameterTable::new();
    table.add("length", "100", "mm", "").unwrap();
    doc.set_parameters(&table);
    let mut p = Properties::of_document(&doc);
    p.set(Property::number("Cut", "", "m").with_expression("length * 2"))
        .unwrap();
    p.write_to(&mut doc.model);
    assert_eq!(Properties::of_document(&doc).text("Cut"), "0.2 m");
    table.set_expression("length", "250").unwrap();
    doc.set_parameters(&table);
    // 2 x 250 mm = 0.5 m
    assert_eq!(Properties::of_document(&doc).text("Cut"), "0.5 m");
}

#[test]
fn every_type_round_trips_by_its_key() {
    for t in PropertyType::ALL {
        assert_eq!(PropertyType::parse(t.key()), Some(t));
    }
}
