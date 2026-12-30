#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The bill of materials as a table (wave 3, agent 3.3): quantities rolled up through the levels,
//! phantom, reference and purchased components, the parts' properties as columns, sorting, item
//! numbers and CSV. Every expected number is counted here by hand from how the assemblies are put
//! together (which file places what, how many times), and the CSV is read back with a reader
//! written in this file, not with the code that wrote it.

use std::path::PathBuf;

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

fn project(name: &str) -> (CommandRegistry, Session, PathBuf) {
    let dir = std::env::temp_dir().join(format!("sf-bomtable-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::new();
    s.project_dir = Some(dir.clone());
    (registry(), s, dir)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

fn code(v: &Value) -> String {
    assert_eq!(v["ok"], json!(false), "{v}");
    v["error"]["code"].as_str().unwrap().to_owned()
}

/// A block part `a` x `b` x `c` with these properties, saved as `file`.
fn part(r: &CommandRegistry, s: &mut Session, file: &str, size: [f64; 3], props: &[(&str, &str)]) {
    ok(&run(r, s, "part.new", json!({})));
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"a": size[0], "b": size[1], "c": size[2]}),
    ));
    for (k, v) in props {
        ok(&run(
            r,
            s,
            "part.property_set",
            json!({"key": k, "value": v}),
        ));
    }
    ok(&run(r, s, "document.save", json!({"path": file})));
}

fn place(r: &CommandRegistry, s: &mut Session, file: &str) -> String {
    ok(&run(r, s, "assembly.place", json!({"path": file})))["occurrence"]
        .as_str()
        .map(str::to_owned)
        .unwrap_or_default()
}

fn save_close(r: &CommandRegistry, s: &mut Session, file: &str) {
    ok(&run(r, s, "document.save", json!({"path": file})));
    let doc = ok(&run(r, s, "document.info", json!({})))["doc"].clone();
    ok(&run(r, s, "document.close", json!({"doc": doc})));
}

/// The names of the components of the active assembly, in the order they were placed.
fn component_names(r: &CommandRegistry, s: &mut Session) -> Vec<String> {
    ok(&run(r, s, "assembly.info", json!({})))["occurrences"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["name"].as_str().unwrap().to_owned())
        .collect()
}

/// The volumes of the three parts, by hand: a bolt 2 x 2 x 10, a plate 100 x 50 x 5, a bracket
/// 10 x 10 x 10.
const BOLT: f64 = 2.0 * 2.0 * 10.0;
const PLATE: f64 = 100.0 * 50.0 * 5.0;
const BRACKET: f64 = 10.0 * 10.0 * 10.0;

/// `sub`: three bolts and a bracket. `ph`: two bolts (made a phantom in the top). `top`: the
/// plate, `sub` twice, a bolt, `ph` (phantom), a bracket (reference) and `sub` once more,
/// purchased.
fn build(r: &CommandRegistry, s: &mut Session) {
    part(
        r,
        s,
        "bolt.sforge",
        [2.0, 2.0, 10.0],
        &[
            ("Supplier", "Acme, \"Fasteners\""),
            ("Cost", "0.5"),
            ("PartNumber", "B-10"),
        ],
    );
    part(r, s, "plate.sforge", [100.0, 50.0, 5.0], &[("Cost", "12")]);
    // a price worked out from what the plate weighs (Mass is in kilograms)
    ok(&run(
        r,
        s,
        "part.property_set",
        json!({"key": "Price", "type": "number", "unit": "EUR", "expression": "Mass * 20"}),
    ));
    ok(&run(r, s, "document.save", json!({"path": "plate.sforge"})));
    part(
        r,
        s,
        "bracket.sforge",
        [10.0, 10.0, 10.0],
        &[("Cost", "3.25"), ("Supplier", "Line\nbreak")],
    );
    ok(&run(r, s, "assembly.new", json!({})));
    for f in [
        "bolt.sforge",
        "bolt.sforge",
        "bolt.sforge",
        "bracket.sforge",
    ] {
        place(r, s, f);
    }
    save_close(r, s, "sub.sforge");
    ok(&run(r, s, "assembly.new", json!({})));
    for f in ["bolt.sforge", "bolt.sforge"] {
        place(r, s, f);
    }
    save_close(r, s, "ph.sforge");
    ok(&run(r, s, "assembly.new", json!({})));
    for f in [
        "plate.sforge",
        "sub.sforge",
        "sub.sforge",
        "bolt.sforge",
        "ph.sforge",
        "bracket.sforge",
        "sub.sforge",
    ] {
        place(r, s, f);
    }
    let names = component_names(r, s);
    assert_eq!(names.len(), 7, "{names:?}");
    ok(&run(
        r,
        s,
        "assembly.set_bom_type",
        json!({"components": [names[4]], "bom_type": "phantom"}),
    ));
    ok(&run(
        r,
        s,
        "assembly.set_bom_type",
        json!({"components": [names[5]], "bom_type": "reference"}),
    ));
    ok(&run(
        r,
        s,
        "assembly.set_bom_type",
        json!({"components": [names[6]], "bom_type": "purchased"}),
    ));
}

fn table(r: &CommandRegistry, s: &mut Session, args: Value) -> Value {
    ok(&run(r, s, "assembly.bom_table", args)).clone()
}

/// (item, level, quantity, total, part number, type) of every row.
fn summary(t: &Value) -> Vec<(String, i64, i64, i64, String, String)> {
    t["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["item"].as_str().unwrap().to_owned(),
                row["level"].as_i64().unwrap(),
                row["quantity"].as_i64().unwrap(),
                row["total"].as_i64().unwrap(),
                row["part_number"].as_str().unwrap().to_owned(),
                row["bom_type"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

fn row(
    item: &str,
    level: i64,
    q: i64,
    t: i64,
    pn: &str,
    ty: &str,
) -> (String, i64, i64, i64, String, String) {
    (item.to_owned(), level, q, t, pn.to_owned(), ty.to_owned())
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6 * b.abs().max(1.0)
}

#[test]
fn quantities_roll_up_through_the_levels_and_the_types_count_as_they_say() {
    let (r, mut s, _) = project("levels");
    build(&r, &mut s);
    // Counted by hand. In the top: the plate once; sub twice (each with 3 bolts and a bracket,
    // so 6 bolts and 2 brackets under it); one bolt of its own, and the phantom's 2 bolts pulled
    // up beside it (3); the reference bracket nowhere; sub once more, purchased: one line, not
    // opened.
    let t = table(&r, &mut s, json!({"view": "structured"}));
    assert_eq!(
        summary(&t),
        vec![
            row("1", 1, 1, 1, "plate", "normal"),
            row("2", 1, 2, 2, "sub", "normal"),
            row("2.1", 2, 3, 6, "B-10", "normal"),
            row("2.2", 2, 1, 2, "bracket", "normal"),
            row("3", 1, 3, 3, "B-10", "normal"),
            row("4", 1, 1, 1, "sub", "purchased"),
        ]
    );
    // each part once: bolts 6 + 3 = 9, brackets 2 (the reference one is not counted), the
    // purchased sub as a part
    let t = table(&r, &mut s, json!({"view": "parts"}));
    assert_eq!(
        summary(&t),
        vec![
            row("1", 1, 1, 1, "plate", "normal"),
            row("2", 1, 9, 9, "B-10", "normal"),
            row("3", 1, 2, 2, "bracket", "normal"),
            row("4", 1, 1, 1, "sub", "purchased"),
        ]
    );
    // only what the top places
    let t = table(&r, &mut s, json!({"view": "top"}));
    assert_eq!(
        summary(&t),
        vec![
            row("1", 1, 1, 1, "plate", "normal"),
            row("2", 1, 2, 2, "sub", "normal"),
            row("3", 1, 3, 3, "B-10", "normal"),
            row("4", 1, 1, 1, "sub", "purchased"),
        ]
    );
    // the bom_type is kept on the component and read back
    let v = ok(&run(&r, &mut s, "assembly.visibility", json!({}))).clone();
    let types: Vec<&str> = v["components"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["bom_type"].as_str().unwrap())
        .collect();
    assert_eq!(
        types,
        [
            "normal",
            "normal",
            "normal",
            "normal",
            "phantom",
            "reference",
            "purchased"
        ]
    );
    // back to normal: the bracket counts again (2 + 1) and the phantom is a line of its own
    let names = component_names(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "assembly.set_bom_type",
        json!({"components": [names[4], names[5]], "bom_type": "normal"}),
    ));
    let t = table(&r, &mut s, json!({"view": "parts"}));
    let brackets = summary(&t).into_iter().find(|x| x.4 == "bracket").unwrap();
    assert_eq!(brackets.3, 3);
    let bolts = summary(&t).into_iter().find(|x| x.4 == "B-10").unwrap();
    assert_eq!(
        bolts.3, 9,
        "the ph sub-assembly still holds the same two bolts"
    );
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "assembly.set_bom_type",
            json!({"components": [names[0]], "bom_type": "virtual"}),
        )),
        "invalid_input"
    );
}

#[test]
fn masses_and_properties_are_columns_and_sorting_keeps_rows_under_their_parent() {
    let (r, mut s, _) = project("columns");
    build(&r, &mut s);
    let t = table(&r, &mut s, json!({"view": "structured"}));
    let ids: Vec<&str> = t["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    // the properties follow the standard columns, by name; PartNumber is the part number column
    assert_eq!(&ids[ids.len() - 3..], ["Cost", "Price", "Supplier"]);
    assert!(!ids.contains(&"PartNumber"));
    let rows = t["rows"].as_array().unwrap();
    // the stand-in material weighs 1 g/cm3: mass = volume / 1000
    let unit = |k: usize| rows[k]["unit_mass_g"].as_f64().unwrap();
    assert!(near(unit(0), PLATE / 1000.0));
    assert!(near(unit(2), BOLT / 1000.0));
    assert!(near(unit(3), BRACKET / 1000.0));
    // one sub: 3 bolts and a bracket; two of them in the top
    assert!(near(unit(1), (3.0 * BOLT + BRACKET) / 1000.0));
    assert!(near(
        rows[1]["total_mass_g"].as_f64().unwrap(),
        2.0 * (3.0 * BOLT + BRACKET) / 1000.0
    ));
    assert_eq!(rows[2]["cells"]["Supplier"], "Acme, \"Fasteners\"");
    assert_eq!(rows[0]["cells"]["Cost"], "12");
    // the plate's price from its mass: 25000 mm3 at 1 g/cm3 is 25 g = 0.025 kg, times 20
    let price = rows[0]["cells"]["Price"].as_str().unwrap();
    let number: f64 = price.split_whitespace().next().unwrap().parse().unwrap();
    assert!(near(number, PLATE / 1000.0 / 1000.0 * 20.0), "{price}");
    assert!(price.ends_with("EUR"), "{price}");
    // sorted by cost, dearest first: among the top lines plate (12), then the bolt line (0.5),
    // then the two subs that have no cost (empty last, in their own order); the sub's own rows
    // stay under it, sorted the same way among themselves: bracket (3.25) before bolt (0.5)
    let t = table(
        &r,
        &mut s,
        json!({"view": "structured", "sort": "Cost", "descending": true}),
    );
    let order: Vec<(String, String)> = summary(&t).into_iter().map(|x| (x.0, x.4)).collect();
    let want: Vec<(String, String)> = [
        ("1", "plate"),
        ("3", "B-10"),
        ("2", "sub"),
        ("2.2", "bracket"),
        ("2.1", "B-10"),
        ("4", "sub"),
    ]
    .iter()
    .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
    .collect();
    assert_eq!(order, want);
    // numbered again in that order
    let t = table(
        &r,
        &mut s,
        json!({"view": "structured", "sort": "Cost", "descending": true, "renumber": true}),
    );
    let items: Vec<String> = summary(&t).into_iter().map(|x| x.0).collect();
    assert_eq!(items, ["1", "2", "3", "3.1", "3.2", "4"]);
    // by total, smallest first, in the parts list: plate 1 and sub 1 (in their order), bracket
    // 2, bolt 9
    let t = table(&r, &mut s, json!({"view": "parts", "sort": "total"}));
    let order: Vec<String> = summary(&t).into_iter().map(|x| x.4).collect();
    assert_eq!(order, ["plate", "sub", "bracket", "B-10"]);
    // a column that does not exist
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "assembly.bom_table",
            json!({"sort": "colour"}),
        )),
        "invalid_input"
    );
}

/// A reader of comma-separated values written for this test (RFC 4180): quoted fields, quotes
/// doubled inside them, line breaks inside quotes, CR LF between records.
fn read_csv(text: &str, sep: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                field.push(c);
            }
        } else if c == '"' {
            quoted = true;
        } else if c == sep {
            row.push(std::mem::take(&mut field));
        } else if c == '\r' {
            assert_eq!(chars.next(), Some('\n'), "a record ends in CR LF");
            row.push(std::mem::take(&mut field));
            rows.push(std::mem::take(&mut row));
        } else {
            assert_ne!(c, '\n', "a bare line break outside quotes");
            field.push(c);
        }
    }
    assert!(
        field.is_empty() && row.is_empty(),
        "the last record has no CR LF"
    );
    rows
}

#[test]
fn csv_reads_back_to_the_same_table_and_is_written_to_a_file() {
    let (r, mut s, dir) = project("csv");
    build(&r, &mut s);
    let t = table(
        &r,
        &mut s,
        json!({"view": "parts", "csv": true, "columns": ["item", "quantity", "part_number", "unit_mass_g", "Supplier"]}),
    );
    let text = t["csv"].as_str().unwrap();
    // the bolt's supplier has a comma and quotes: quoted, the quotes doubled
    assert!(text.contains("\"Acme, \"\"Fasteners\"\"\""), "{text}");
    let back = read_csv(text, ',');
    assert_eq!(
        back[0],
        [
            "Item",
            "Quantity",
            "Part number",
            "Unit mass (g)",
            "Supplier"
        ]
    );
    assert_eq!(back.len(), 5);
    // by hand: bolt 9, 0.04 g; bracket 1.00 g with a line break in its supplier
    assert_eq!(back[2], ["2", "9", "B-10", "0.04", "Acme, \"Fasteners\""]);
    assert_eq!(back[3], ["3", "2", "bracket", "1.00", "Line\nbreak"]);
    // every cell of the answer is in the CSV
    for (k, row) in t["rows"].as_array().unwrap().iter().enumerate() {
        for (c, id) in ["item", "quantity", "part_number", "unit_mass_g", "Supplier"]
            .iter()
            .enumerate()
        {
            assert_eq!(back[k + 1][c], row["cells"][*id].as_str().unwrap());
        }
    }
    // to a file, with semicolons and decimal commas
    let w = ok(&run(
        &r,
        &mut s,
        "assembly.bom_export",
        json!({"path": "list", "view": "parts", "separator": ";", "columns": ["part_number", "total", "total_mass_g"]}),
    ))
    .clone();
    assert!(w["path"].as_str().unwrap().ends_with("list.csv"));
    let text = std::fs::read_to_string(dir.join("list.csv")).unwrap();
    let back = read_csv(&text, ';');
    // nine bolts of 0.04 g: 0.36 g; the plate 25 g
    assert_eq!(back[2], ["B-10", "9", "0,36"]);
    assert_eq!(back[1], ["plate", "1", "25,00"]);
    // not over a file that is there, unless asked
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "assembly.bom_export",
            json!({"path": "list.csv"}),
        )),
        "file_exists"
    );
    ok(&run(
        &r,
        &mut s,
        "assembly.bom_export",
        json!({"path": "list.csv", "overwrite": true, "header": false}),
    ));
    let text = std::fs::read_to_string(dir.join("list.csv")).unwrap();
    assert_eq!(
        read_csv(&text, ',').len(),
        6,
        "six structured rows, no heading"
    );
}
