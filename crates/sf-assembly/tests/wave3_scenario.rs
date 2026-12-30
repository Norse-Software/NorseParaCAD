#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Wave 3 end to end (agent 3.6): an own catalogue with supplier data, variants placed in a
//! sub-assembly and an assembly, and the bill of materials with its quantities, costs, masses and
//! CSV. Every expected number is counted here from how the parts were placed and what the rows
//! of the catalogue say, with a CSV reader of this file's own.

use std::path::PathBuf;
use std::rc::Rc;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn registry() -> CommandRegistry {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    sf_assembly::commands::register(&mut r);
    r
}

struct T {
    r: Rc<CommandRegistry>,
    s: Session,
    dir: PathBuf,
}

impl T {
    fn new(name: &str) -> T {
        let dir = std::env::temp_dir().join(format!("sf-w3scn-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let r = Rc::new(registry());
        let mut s = Session::new();
        s.project_dir = Some(dir.clone());
        s.attach_registry(r.clone());
        T { r, s, dir }
    }

    fn run(&mut self, name: &str, args: Value) -> Value {
        self.r.call(&mut self.s, name, args).0
    }

    fn ok(&mut self, name: &str, args: Value) -> Value {
        let v = self.run(name, args);
        assert_eq!(v["ok"], json!(true), "{name}: {v}");
        v["result"].clone()
    }
}

/// The first number in a cell (`2.5`, `2.5 EUR`, `0.0157 kg`).
fn number(cell: &str) -> f64 {
    let t: String = cell
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_digit() || matches!(c, '.' | '-'))
        .collect();
    t.parse()
        .unwrap_or_else(|_| panic!("no number in {cell:?}"))
}

/// The cells of a CSV text without quoted fields: records end in CR LF, fields in commas.
fn plain_csv(text: &str) -> Vec<Vec<String>> {
    assert!(text.ends_with("\r\n"), "{text:?}");
    assert!(
        !text.contains('"'),
        "no quotes are needed in this data: {text:?}"
    );
    text.trim_end_matches("\r\n")
        .split("\r\n")
        .map(|l| l.split(',').map(str::to_owned).collect())
        .collect()
}

fn cell<'a>(row: &'a Value, id: &str) -> &'a str {
    row["cells"][id].as_str().unwrap()
}

#[test]
fn a_catalogue_variant_assembly_gives_a_bill_of_materials_with_hand_counted_quantities_costs_and_csv()
 {
    let mut t = T::new("bom");
    // the part: a box w x d x h
    t.ok("part.new", json!({}));
    for (n, v) in [("w", 20), ("d", 10), ("h", 5)] {
        t.ok("param.set", json!({"name": n, "expression": v}));
    }
    t.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": "w", "b": "d", "c": "h"}),
    );
    t.ok(
        "catalog.own_create",
        json!({"name": "Block", "currency": "EUR"}),
    );
    // three variants with supplier data: sizes 40x10x5, 20x10x60 (h = 3 w), 20x10x5
    t.ok(
        "catalog.own_set_row",
        json!({"entry": "Block", "variant": "B-40", "values": {"w": 40},
               "properties": {"Vendor": "Alpha", "ArticleNumber": "B40-123", "Cost": 2.5, "Mass": 0.0157}}),
    );
    t.ok(
        "catalog.own_set_row",
        json!({"entry": "Block", "variant": "B-tall", "values": {"h": "w * 3"},
               "properties": {"Vendor": "Beta", "ArticleNumber": "BT-1", "Cost": 4}}),
    );
    t.ok(
        "catalog.own_set_row",
        json!({"entry": "Block", "variant": "Default",
               "properties": {"Vendor": "Gamma", "ArticleNumber": "D-0", "Cost": 1.5}}),
    );
    // sub-assembly `pair`: two tall blocks
    t.ok("assembly.new", json!({}));
    for x in [0, 100] {
        t.ok(
            "catalog.own_insert",
            json!({"entry": "Block", "variant": "B-tall", "position": [x, 0, 0]}),
        );
    }
    t.ok("document.save", json!({"path": "pair.sforge"}));
    // the top: three B-40, `pair` twice, one Default
    t.ok("assembly.new", json!({}));
    for x in [0, 100, 200] {
        t.ok(
            "catalog.own_insert",
            json!({"entry": "Block", "variant": "B-40", "position": [x, 0, 0]}),
        );
    }
    // one tall block of its own first, so that the part is met in two places
    t.ok(
        "catalog.own_insert",
        json!({"entry": "Block", "variant": "B-tall", "position": [250, 0, 0]}),
    );
    for x in [300, 600] {
        t.ok(
            "assembly.place",
            json!({"path": "pair.sforge", "position": [x, 0, 0]}),
        );
    }
    t.ok(
        "catalog.own_insert",
        json!({"entry": "Block", "variant": "Default", "position": [900, 0, 0]}),
    );
    t.ok("document.save", json!({"path": "top.sforge"}));

    // -- the parts list: each part once, with what the whole assembly holds of it
    let parts = t.ok(
        "assembly.bom_table",
        json!({"view": "parts", "sort": "ArticleNumber",
               "columns": ["item", "total", "ArticleNumber", "Vendor", "Cost", "unit_mass_g", "total_mass_g"]}),
    );
    let rows = parts["rows"].as_array().unwrap();
    // by hand: B-40 three, B-tall 2 x 2 in the pairs and one of its own = 5, Default one; sorted
    // by article number
    let want: [(&str, u64, &str, f64, f64); 3] = [
        ("B40-123", 3, "Alpha", 2.5, 2000.0 / 1000.0),
        ("BT-1", 5, "Beta", 4.0, 12000.0 / 1000.0),
        ("D-0", 1, "Gamma", 1.5, 1000.0 / 1000.0),
    ];
    assert_eq!(rows.len(), 3, "{parts}");
    let mut cost = 0.0;
    for (row, (art, total, vendor, unit_cost, grams)) in rows.iter().zip(want) {
        assert_eq!(cell(row, "ArticleNumber"), art);
        assert_eq!(row["total"], json!(total), "{art}");
        assert_eq!(cell(row, "Vendor"), vendor);
        assert!(
            (number(cell(row, "Cost")) - unit_cost).abs() < 1e-9,
            "{art}: {row}"
        );
        cost += total as f64 * unit_cost;
        // masses at density 1 g/cm3 are volume / 1000: the measured ones; a part with a
        // supplier mass shows that as its Mass property, in kilograms
        if art != "B40-123" {
            assert!(
                (row["unit_mass_g"].as_f64().unwrap() - grams).abs() < 1e-6,
                "{art}: {row}"
            );
            assert!(
                (row["total_mass_g"].as_f64().unwrap() - grams * total as f64).abs() < 1e-6,
                "{art}"
            );
        }
    }
    // 3 x 2.5 + 5 x 4 + 1 x 1.5
    assert!((cost - 29.0).abs() < 1e-9);

    // -- the structured list: items, the quantity in each parent and the total
    let tree = t.ok(
        "assembly.bom_table",
        json!({"view": "structured", "columns": ["item", "quantity", "total", "ArticleNumber"]}),
    );
    let lines: Vec<(String, u64, u64)> = tree["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["item"].as_str().unwrap().to_owned(),
                r["quantity"].as_u64().unwrap(),
                r["total"].as_u64().unwrap(),
            )
        })
        .collect();
    // 1 B-40 (3); 2 the tall block on its own (1); 3 pair (2) holding 3.1 B-tall (2 in the pair,
    // 4 in all); 4 Default (1)
    assert_eq!(
        lines,
        [
            ("1".to_owned(), 3, 3),
            ("2".to_owned(), 1, 1),
            ("3".to_owned(), 2, 2),
            ("3.1".to_owned(), 2, 4),
            ("4".to_owned(), 1, 1),
        ]
    );

    // -- the CSV text, written out by hand
    let csv = t.ok(
        "assembly.bom_table",
        json!({"view": "parts", "sort": "ArticleNumber", "csv": true,
               "columns": ["total", "ArticleNumber", "Vendor"]}),
    );
    let text = csv["csv"].as_str().unwrap();
    let back = plain_csv(text);
    assert_eq!(back.len(), 4);
    assert_eq!(
        back[1..],
        [
            ["3", "B40-123", "Alpha"],
            ["5", "BT-1", "Beta"],
            ["1", "D-0", "Gamma"]
        ]
    );
    assert_eq!(back[0].len(), 3);
    // the same table to a file
    t.ok(
        "assembly.bom_export",
        json!({"path": "list", "view": "parts", "sort": "ArticleNumber",
               "columns": ["total", "ArticleNumber", "Vendor"]}),
    );
    let file = std::fs::read_to_string(t.dir.join("list.csv")).unwrap();
    assert_eq!(file, text);

    // -- the volumes of the placed variants are the sizes of their rows
    let m = t.ok("assembly.measure", json!({}));
    let volumes: f64 = m["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["volume"].as_f64().unwrap())
        .sum();
    // B-40 x 3, five tall blocks (two in each of the two pairs, one alone), Default
    let want = 3.0 * 40.0 * 10.0 * 5.0 + 5.0 * 20.0 * 10.0 * 60.0 + 20.0 * 10.0 * 5.0;
    assert!((volumes - want).abs() < 1e-3, "{volumes} vs {want}");
}
