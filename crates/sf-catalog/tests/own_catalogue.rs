#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The user's own catalogue as data: the entry file, rows with supplier data, and CSV in and out.
//! Every expected value is written out here by hand, not computed by the code under test.

use std::collections::BTreeMap;

use serde_json::json;
use sf_catalog::own::{self, Entry};

fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

fn bracket() -> Entry {
    let mut e = Entry::new("Angle bracket");
    e.currency = "EUR".to_owned();
    e.set_columns(&["w".to_owned(), "h".to_owned()]).unwrap();
    e.set_row(
        "AB-40",
        &map(&[("w", "40"), ("h", "30")]),
        &map(&[
            ("Vendor", "Example \"Steel\", Ltd"),
            ("ArticleNumber", "123-40"),
            ("Cost", "2.5"),
            ("Mass", "0.12"),
        ]),
    )
    .unwrap();
    e.set_row(
        "AB-60",
        &map(&[("w", "60"), ("h", "w / 2")]),
        &map(&[("Vendor", "Example; Two"), ("Cost", "3,75")]),
    )
    .unwrap();
    e
}

#[test]
fn a_new_entry_has_the_supplier_columns_and_its_file_reads_back_with_unknown_members_kept() {
    let e = bracket();
    assert_eq!(e.properties, ["Vendor", "ArticleNumber", "Cost", "Mass"]);
    // a decimal comma is stored as a point
    assert_eq!(e.row("AB-60").unwrap().properties["Cost"], "3.75");
    let mut v = e.to_json();
    assert_eq!(v["format"], "norse-paracad-own-catalogue-entry");
    assert_eq!(v["version"], 1);
    assert_eq!(v["rows"][1]["values"]["h"], "w / 2");
    v["made_by_a_later_version"] = json!({"x": 1});
    let back = Entry::from_json(&v).unwrap();
    assert_eq!(back.rows, e.rows);
    assert_eq!(back.to_json()["made_by_a_later_version"], json!({"x": 1}));
    // a newer format is refused, with why
    v["version"] = json!(2);
    let why = Entry::from_json(&v).unwrap_err();
    assert!(why.contains("newer version"), "{why}");
    v["version"] = json!(1);
    v["format"] = json!("something else");
    assert!(Entry::from_json(&v).is_err());
}

#[test]
fn rows_are_checked_cells_only_for_columns_numbers_where_numbers_are_meant() {
    let mut e = bracket();
    let bad = e.set_row("X", &map(&[("depth", "5")]), &BTreeMap::new());
    assert!(bad.unwrap_err().contains("not a column"));
    let bad = e.set_row("X", &BTreeMap::new(), &map(&[("Cost", "cheap")]));
    assert!(bad.unwrap_err().contains("is a number"));
    let bad = e.set_row("X", &BTreeMap::new(), &map(&[("2nd", "a")]));
    assert!(bad.unwrap_err().contains("not a valid property name"));
    let bad = e.set_row("../up", &BTreeMap::new(), &BTreeMap::new());
    assert!(bad.is_err());
    assert_eq!(e.rows.len(), 2, "nothing was added by the refused rows");
    // a new property becomes a column; an empty text clears a value
    e.set_row(
        "AB-40",
        &BTreeMap::new(),
        &map(&[("Colour", "zinc"), ("Mass", "")]),
    )
    .unwrap();
    assert_eq!(e.properties.last().unwrap(), "Colour");
    let r = e.row("AB-40").unwrap();
    assert!(!r.properties.contains_key("Mass"));
    assert_eq!(r.properties["Cost"], "2.5");
    // dropping a property column drops its values
    e.set_property_columns(&["Vendor".to_owned(), "Cost".to_owned()])
        .unwrap();
    assert!(
        !e.row("AB-40")
            .unwrap()
            .properties
            .contains_key("ArticleNumber")
    );
    e.rename_row("AB-40", "AB-45").unwrap();
    assert!(e.rename_row("AB-45", "AB-60").is_err());
    e.delete_row("AB-45").unwrap();
    assert_eq!(e.rows.len(), 1);
}

#[test]
fn the_csv_of_an_entry_is_written_as_the_standard_says_and_read_back_to_the_same_table() {
    let e = bracket();
    let text = own::to_csv(&e, ',');
    // written out by hand: quotes around fields with the separator or a quote, quotes doubled
    let expected = "Variant,w,h,Vendor,ArticleNumber,Cost,Mass\r\n\
AB-40,40,30,\"Example \"\"Steel\"\", Ltd\",123-40,2.5,0.12\r\n\
AB-60,60,w / 2,Example; Two,,3.75,\r\n";
    assert_eq!(text, expected);
    let table = own::parse_csv(&text).unwrap();
    assert_eq!(table[1][3], "Example \"Steel\", Ltd");
    let mut fresh = Entry::new("Angle bracket");
    let r = own::apply_csv(&mut fresh, &table, &["w".to_owned(), "h".to_owned()], true).unwrap();
    assert_eq!(r.added, ["AB-40", "AB-60"]);
    assert_eq!(r.new_columns, ["w", "h"]);
    assert_eq!(fresh.rows, e.rows);
    assert_eq!(fresh.columns, e.columns);
}

#[test]
fn a_semicolon_file_from_a_spreadsheet_with_decimal_commas_is_read() {
    // as a spreadsheet set to a comma-decimal locale saves it: a byte order mark, semicolons,
    // decimal commas, a quoted field across a line break, a blank line
    let text =
        "\u{feff}Variant;w;Cost;Note\r\nAB-80;80;4,20;\"two\r\nlines\"\r\n\r\nAB-40;;1,5;plain\r\n";
    assert_eq!(own::detect_separator(text), ';');
    let table = own::parse_csv(text).unwrap();
    assert_eq!(table.len(), 3);
    let mut e = bracket();
    let r = own::apply_csv(&mut e, &table, &["w".to_owned(), "h".to_owned()], false).unwrap();
    assert_eq!(r.added, ["AB-80"]);
    assert_eq!(r.changed, ["AB-40"]);
    assert_eq!(r.new_properties, ["Note"]);
    let row = e.row("AB-80").unwrap();
    assert_eq!(row.values["w"], "80");
    assert_eq!(row.properties["Cost"], "4.20");
    assert_eq!(row.properties["Note"], "two\r\nlines");
    // an empty cell leaves the parameter as the part has it: AB-40's w is taken out, h stays
    let ab40 = e.row("AB-40").unwrap();
    assert!(!ab40.values.contains_key("w"));
    assert_eq!(ab40.values["h"], "30");
    assert_eq!(ab40.properties["Cost"], "1.5");
    assert_eq!(
        ab40.properties["ArticleNumber"], "123-40",
        "kept: not in the file"
    );
    // with replace, the file's rows are the rows: AB-60 (not in the file) is gone and AB-40 is
    // only what the file says
    let r = own::apply_csv(&mut e, &table, &["w".to_owned(), "h".to_owned()], true).unwrap();
    assert_eq!(r.added, ["AB-80", "AB-40"]);
    let names: Vec<&str> = e.rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["AB-80", "AB-40"]);
    assert!(
        !e.row("AB-40")
            .unwrap()
            .properties
            .contains_key("ArticleNumber")
    );
}

#[test]
fn a_wrong_line_changes_nothing_and_is_named() {
    let mut e = bracket();
    let before = e.clone();
    for (text, says) in [
        ("Variant,w\nA,1\nA,2\n", "line 3"),
        ("Variant,Cost\nA,lots\n", "line 2"),
        ("Name,w\nA,1,2\n", "line 2"),
        ("w,h\n1,2\n", "first column"),
        ("Variant,w\n\"A,1\n", "not closed"),
    ] {
        let why = own::parse_csv(text)
            .and_then(|t| own::apply_csv(&mut e, &t, &["w".to_owned()], true))
            .unwrap_err();
        assert!(why.contains(says), "{text:?}: {why}");
        assert_eq!(e, before);
    }
}

#[test]
fn entries_are_kept_one_folder_each_and_found_by_name_or_slug() {
    let dir = std::env::temp_dir().join(format!("sf-own-cat-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let e = bracket();
    assert_eq!(e.slug(), "angle-bracket");
    own::write_entry(&dir.join(e.slug()), &e).unwrap();
    let other = Entry::new("Motor (small)");
    assert_eq!(other.slug(), "motor-small");
    own::write_entry(&dir.join(other.slug()), &other).unwrap();
    std::fs::create_dir_all(dir.join("broken")).unwrap();
    std::fs::write(dir.join("broken").join(own::ENTRY_FILE), "{").unwrap();
    let (all, skipped) = own::load_folder(&dir);
    let names: Vec<&str> = all.iter().map(|(_, e)| e.name.as_str()).collect();
    assert_eq!(names, ["Angle bracket", "Motor (small)"]);
    assert_eq!(skipped.len(), 1);
    assert_eq!(own::find_entry(&dir, "angle bracket").unwrap().1, e);
    assert_eq!(
        own::find_entry(&dir, "motor-small").unwrap().1.name,
        "Motor (small)"
    );
    assert!(
        own::find_entry(&dir, "nothing")
            .unwrap_err()
            .contains("Angle bracket")
    );
    let _ = std::fs::remove_dir_all(&dir);
}
