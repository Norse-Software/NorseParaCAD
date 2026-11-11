#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Where the catalogue's numbers come from, as an agent asks for it: `catalog.sources` lists the
//! registry, `catalog.list` and `catalog.dimensions` say the source and the verified flag of what
//! they answer, and a part made from the catalogue carries them in its properties. The expected
//! values are written here from the data policy (docs/CATALOGUE-DATA.md), not read from the crate.

use std::rc::Rc;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn registry() -> CommandRegistry {
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    sf_catalog::register(&mut r);
    r
}

fn setup() -> (Rc<CommandRegistry>, Session) {
    sf_kernel::init();
    let r = Rc::new(registry());
    let mut s = Session::new();
    s.attach_registry(Rc::clone(&r));
    (r, s)
}

fn ok(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    let v = r.call(s, name, args).0;
    assert_eq!(v["ok"], json!(true), "{v}");
    v["result"].clone()
}

#[test]
fn the_sources_command_lists_every_standard_the_kinds_cite_with_an_allowed_licence() {
    let (r, mut s) = setup();
    let all = ok(&r, &mut s, "catalog.sources", json!({}));
    let sources = all["sources"].as_array().unwrap();
    // one source per standard of the 21 kinds (two share EN 10219-2), and the program's own
    let cited: Vec<&str> = sources.iter().filter_map(|x| x["cites"].as_str()).collect();
    for std in [
        "ISO 4017",
        "ISO 4014",
        "ISO 4762",
        "ISO 10642",
        "ISO 4032",
        "ISO 4035",
        "ISO 7089",
        "ISO 2338",
        "ISO 8734",
        "ISO 2339",
        "ISO 15",
        "DIN 471",
        "DIN 472",
        "DIN 6885-1",
        "ISO 3601-1",
        "EN 10219-2",
        "EN 10056-1",
        "EN 10058",
        "DIN 1025-5",
        "DIN 1026-1",
    ] {
        assert!(cited.contains(&std), "{std} is cited");
    }
    // and seven more whose formulas the generator kinds apply (P1), with the ISO 54 modules
    for std in [
        "ISO 21771",
        "ISO 53",
        "ISO 54",
        "EN 13906-1",
        "EN 13906-2",
        "EN 13906-3",
        "ISO 606",
    ] {
        assert!(cited.contains(&std), "{std} is cited");
    }
    assert_eq!(sources.len(), 21 + 7, "{cited:?}");
    let allowed = [
        "facts",
        "MIT",
        "CC0-1.0",
        "BSD-2-Clause",
        "BSD-3-Clause",
        "Apache-2.0",
        "CC-BY-4.0",
    ];
    assert_eq!(all["licences_allowed"], json!(allowed));
    for x in sources {
        let lic = x["licence"].as_str().unwrap();
        assert!(allowed.contains(&lic), "{x}");
        assert!(x["use"].is_string() && x["title"].is_string(), "{x}");
    }
    // the bolt standards are used by their kind and by the series of lengths
    let iso4017 = sources.iter().find(|x| x["id"] == "iso4017").unwrap();
    assert_eq!(iso4017["kinds"], json!(["iso4017"]));
    assert_eq!(iso4017["rows"], 11);
    assert_eq!(iso4017["series"], json!(["bolt_lengths"]));
    assert_eq!(iso4017["licence"], "facts");
    assert_eq!(iso4017["use"], "values re-keyed");
    let own = sources.iter().find(|x| x["id"] == "own").unwrap();
    assert_eq!(own["licence"], "MIT");
    assert_eq!(own["series"], json!(["profile_lengths"]));
    // every row there is, all unverified
    assert!(all["rows"].as_u64().unwrap() > 250);
    assert_eq!(all["rows"], all["unverified_rows"]);
}

#[test]
fn the_sources_of_one_kind_or_one_source_and_the_errors() {
    let (r, mut s) = setup();
    let one = ok(&r, &mut s, "catalog.sources", json!({"kind": "ISO 15"}));
    let ids: Vec<&str> = one["sources"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|x| x["id"].as_str())
        .collect();
    assert_eq!(ids, ["iso15"]);
    // ISO 15 has 13 bearings in each of the series 60, 62 and 63
    assert_eq!(one["rows"], 39);
    let profile = ok(&r, &mut s, "catalog.sources", json!({"kind": "ipe"}));
    let ids: Vec<&str> = profile["sources"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|x| x["id"].as_str())
        .collect();
    assert_eq!(
        ids,
        ["din1025-5", "own"],
        "the beam and its suggested lengths"
    );
    let own = ok(&r, &mut s, "catalog.sources", json!({"id": "own"}));
    assert_eq!(own["sources"].as_array().unwrap().len(), 1);
    let v = r
        .call(&mut s, "catalog.sources", json!({"id": "gpl-table"}))
        .0;
    assert_eq!(v["error"]["code"], "unknown_source");
    assert!(v["error"]["hint"].as_str().unwrap().contains("iso4017"));
    let v = r
        .call(&mut s, "catalog.sources", json!({"kind": "iso9999"}))
        .0;
    assert_eq!(v["error"]["code"], "unknown_kind");
}

#[test]
fn list_and_dimensions_say_the_source_and_that_the_row_is_unverified() {
    let (r, mut s) = setup();
    let list = ok(&r, &mut s, "catalog.list", json!({}));
    let kinds = list["kinds"].as_array().unwrap();
    // the 21 kinds of the tables and the 8 generator kinds (whose source is the standard whose
    // formulas they apply)
    assert_eq!(kinds.len(), 21 + 8);
    for k in kinds {
        assert_eq!(k["verified"], "unverified", "{}", k["id"]);
        let first = k["sources"][0].as_str().unwrap();
        // a standard's source id is its designation, written small and without spaces
        let want = k["standard"]
            .as_str()
            .unwrap()
            .to_lowercase()
            .replace(' ', "");
        assert_eq!(first, want, "{}", k["id"]);
    }
    let d = ok(
        &r,
        &mut s,
        "catalog.dimensions",
        json!({"kind": "ISO 4017", "size": "m8", "length": 30}),
    );
    assert_eq!(d["verified"], "unverified");
    assert_eq!(d["source"]["summary"], "ISO 4017 (values re-keyed)");
    assert_eq!(d["source"]["licence"], "facts");
    assert_eq!(d["source"]["checked"], "");
    assert_eq!(d["source"]["sources"][0]["cites"], "ISO 4017");
    assert_eq!(d["lengths_source"]["sources"].as_array().unwrap().len(), 4);
    // the numbers are as before
    assert_eq!(d["dimensions"]["s"], 13.0);
    assert_eq!(d["dimensions"]["k"], 5.3);
    let b = ok(
        &r,
        &mut s,
        "catalog.dimensions",
        json!({"kind": "iso15", "size": "6204"}),
    );
    assert_eq!(b["source"]["summary"], "ISO 15 (values re-keyed)");
    assert!(
        b.get("lengths_source").is_none(),
        "a bearing has no lengths"
    );
    assert_eq!(
        (b["dimensions"]["d"].clone(), b["dimensions"]["D"].clone()),
        (json!(20.0), json!(47.0))
    );
}

#[test]
fn a_made_part_carries_its_source_and_flag_in_its_properties() {
    let (r, mut s) = setup();
    let made = ok(
        &r,
        &mut s,
        "catalog.make",
        json!({"kind": "iso4032", "size": "M10"}),
    );
    assert_eq!(made["verified"], "unverified");
    assert_eq!(made["source"]["summary"], "ISO 4032 (values re-keyed)");
    let doc = made["doc"].as_str().unwrap().to_owned();
    let model = s.entry(Some(&doc)).unwrap().1.doc.model.clone();
    assert_eq!(model["properties"]["Source"], "ISO 4032 (values re-keyed)");
    assert_eq!(model["properties"]["Verified"], "unverified");
    assert_eq!(model["properties"]["Standard"], "ISO 4032");
}
