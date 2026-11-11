#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Values picked from a list, multi-value parameters, shared parameter files and spreadsheets.

use std::collections::HashMap;

use sf_core::expr::{evaluate, evaluate_lists};
use sf_core::paramlink::{Link, SourceParam, parse_csv, parse_shared, shared_json};
use sf_core::params::ParameterTable;

fn scope(pairs: &[(&str, f64)]) -> HashMap<String, f64> {
    pairs.iter().map(|(k, v)| ((*k).to_owned(), *v)).collect()
}

#[test]
fn a_list_picks_the_value_at_its_index_and_a_list_alone_is_still_refused() {
    let s = scope(&[("pick", 1.0), ("w", 10.0)]);
    assert_eq!(evaluate_lists("[1, 1.5, 2][pick]", &s).unwrap(), 1.5);
    assert_eq!(evaluate_lists("[1, 1.5, 2][2]", &s).unwrap(), 2.0);
    // the values and the index are expressions
    assert_eq!(evaluate_lists("[w / 2, w * 2][pick]", &s).unwrap(), 20.0);
    assert_eq!(evaluate_lists("[1, 2, 3][pick + 1]", &s).unwrap(), 3.0);
    assert_eq!(evaluate_lists("[max(1, 2), 5][0]", &s).unwrap(), 2.0);
    // any other text goes the old way, with the old messages
    assert_eq!(evaluate_lists("w * 2", &s).unwrap(), 20.0);
    assert_eq!(
        evaluate_lists("[1, 2]", &s).unwrap_err().0,
        evaluate("[1, 2]", &s).unwrap_err().0
    );
    assert_eq!(
        evaluate("[1, 2][0]", &s).unwrap_err().0,
        "Subscript is not allowed in an expression"
    );
}

#[test]
fn a_bad_index_is_explained() {
    let s = scope(&[("pick", 5.0)]);
    let e = evaluate_lists("[1, 1.5, 2][pick]", &s).unwrap_err().0;
    assert!(
        e.contains("outside the list") && e.contains("3 values (0 to 2)"),
        "{e}"
    );
    let e = evaluate_lists("[1, 2][0.5]", &s).unwrap_err().0;
    assert!(e.contains("whole number"), "{e}");
    let e = evaluate_lists("[1, 2][-1]", &s).unwrap_err().0;
    assert!(e.contains("outside the list"), "{e}");
    let e = evaluate_lists("[1, , 2][0]", &s).unwrap_err().0;
    assert!(e.contains("empty value"), "{e}");
    assert!(
        evaluate_lists("[1, 2][nope]", &s)
            .unwrap_err()
            .0
            .contains("not defined")
    );
}

#[test]
fn a_parameter_table_follows_the_list_and_sees_the_dependency_on_the_index() {
    let mut t = ParameterTable::new();
    // thickness is declared before the index it reads: the order of evaluation follows the names
    t.add("thickness", "[1, 1.5, 2][pick]", "mm", "").unwrap();
    t.add("pick", "2", "", "").unwrap();
    assert_eq!(t.get("thickness").unwrap().value, 2.0);
    t.set_expression("pick", "0").unwrap();
    assert_eq!(t.get("thickness").unwrap().value, 1.0);
    assert_eq!(t.dependents("pick"), vec!["thickness".to_owned()]);
}

#[test]
fn a_multi_value_parameter_has_its_list_and_the_value_in_use() {
    let mut t = ParameterTable::new();
    t.set_values(
        "t",
        &["1".into(), "1.5".into(), "w / 5".into()],
        1,
        Some("mm"),
        None,
    )
    .unwrap();
    t.add("w", "10", "mm", "").unwrap();
    assert_eq!(t.get("t").unwrap().value, 1.5);
    t.select("t", 2).unwrap();
    assert_eq!(t.get("t").unwrap().value, 2.0);
    assert_eq!(t.get("t").unwrap().selected(), 2);
    // the list is stored with the parameter and comes back from the stored form
    let again = ParameterTable::from_json(&t.to_json());
    let p = again.get("t").unwrap();
    assert_eq!(p.values().unwrap(), vec!["1", "1.5", "w / 5"]);
    assert_eq!(p.selected(), 2);
    assert_eq!(p.value, 2.0);
    // errors
    assert!(
        t.select("t", 3)
            .unwrap_err()
            .contains("outside the list of `t`")
    );
    assert!(t.select("w", 0).unwrap_err().contains("has one value"));
    assert!(t.select("nope", 0).unwrap_err().contains("no parameter"));
    assert!(
        t.set_values("u", &["1".into()], 0, None, None)
            .unwrap_err()
            .contains("at least 2")
    );
    assert!(
        t.set_values("u", &["1".into(), "2".into()], 2, None, None)
            .unwrap_err()
            .contains("outside the list")
    );
    // a value that depends on itself shows as the circular reference it is
    t.set_values("c", &["c + 1".into(), "2".into()], 0, None, None)
        .unwrap();
    assert!(!t.get("c").unwrap().error.is_empty());
}

#[test]
fn a_csv_from_a_spreadsheet_is_read_by_its_header_with_either_delimiter() {
    let rows = parse_csv("name,value,unit,comment\nwidth,40,mm,the width\nheight,width / 2,mm,\n")
        .unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].name, "width");
    assert_eq!(rows[0].expression, "40");
    assert_eq!(rows[0].comment, "the width");
    assert_eq!(rows[1].expression, "width / 2");
    // semicolons, the columns in another order, a decimal comma, quotes, a byte order mark
    let rows = parse_csv("\u{feff}Value;Name;Comment\n1,5;gap;\"a; b\"\n2;cut;\r\n").unwrap();
    assert_eq!(rows[0].name, "gap");
    assert_eq!(rows[0].expression, "1.5");
    assert_eq!(rows[0].comment, "a; b");
    assert_eq!(rows[0].unit, "mm");
    assert_eq!(rows[1].name, "cut");
    // tabs
    let rows = parse_csv("name\tvalue\tunit\nr\t3\tdeg\n").unwrap();
    assert_eq!(rows[0].unit, "deg");
}

#[test]
fn a_bad_csv_says_which_row_is_wrong() {
    for (text, needle) in [
        ("", "file is empty"),
        ("a,b\n1,2\n", "no `name` column"),
        ("name,x\nw,1\n", "no `value` column"),
        (
            "name,value\n3d,1\n",
            "row 2: `3d` is not a valid parameter name",
        ),
        ("name,value\nw,1\nw,2\n", "row 3: `w` is in the file twice"),
        ("name,value\nw,\n", "row 2: `w` has no value"),
        ("name,value\n", "no parameters"),
        ("name,value\nsin,1\n", "not a valid parameter name"),
    ] {
        let e = parse_csv(text).unwrap_err();
        assert!(e.contains(needle), "{text:?}: {e}");
    }
}

#[test]
fn a_shared_parameter_file_round_trips_and_a_bad_one_is_explained() {
    let rows = vec![
        SourceParam {
            name: "thickness".into(),
            expression: "2".into(),
            unit: "mm".into(),
            comment: "sheet".into(),
        },
        SourceParam {
            name: "gap".into(),
            expression: "thickness / 2".into(),
            unit: "mm".into(),
            comment: String::new(),
        },
    ];
    assert_eq!(parse_shared(&shared_json(&rows)).unwrap(), rows);
    assert!(
        parse_shared("not json")
            .unwrap_err()
            .contains("not a parameter file")
    );
    assert!(
        parse_shared("{}")
            .unwrap_err()
            .contains("no `parameters` list")
    );
    assert!(
        parse_shared(r#"{"parameters":[{"name":"a b"}]}"#)
            .unwrap_err()
            .contains("not a valid parameter name")
    );
}

#[test]
fn linked_parameters_are_read_again_from_their_file_and_keep_the_last_values_when_it_is_away() {
    let dir = std::env::temp_dir().join(format!("sf-link-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("shared.sfparams");
    let write = |t: &str| {
        std::fs::write(
            &file,
            shared_json(&[SourceParam {
                name: "thickness".into(),
                expression: t.into(),
                unit: "mm".into(),
                comment: String::new(),
            }]),
        )
        .unwrap();
    };
    write("2");
    let mut t = ParameterTable::new();
    let link = Link {
        file: "shared.sfparams".into(),
        name: "thickness".into(),
        kind: "file".into(),
    };
    let src = SourceParam {
        name: "thickness".into(),
        expression: "2".into(),
        unit: "mm".into(),
        comment: String::new(),
    };
    t.set_link("thickness", &link, &src).unwrap();
    t.add("double", "thickness * 2", "mm", "").unwrap();
    assert_eq!(t.get("double").unwrap().value, 4.0);
    // the file changes
    write("3.5");
    let r = t.refresh_links(&dir);
    assert_eq!(r.changed, vec!["thickness".to_owned()]);
    assert_eq!(t.get("double").unwrap().value, 7.0);
    assert_eq!(r.files, vec![file.clone()]);
    // survives the stored form
    let mut again = ParameterTable::from_json(&t.to_json());
    assert_eq!(again.links().len(), 1);
    // the file goes: the last values stay and it is said
    std::fs::remove_file(&file).unwrap();
    let r = again.refresh_links(&dir);
    assert!(r.changed.is_empty());
    assert!(r.notes[0].contains("last values are kept"), "{:?}", r.notes);
    assert_eq!(again.get("double").unwrap().value, 7.0);
    // the parameter is dropped from the file: noted too
    write("1");
    std::fs::write(
        &file,
        shared_json(&[SourceParam {
            name: "other".into(),
            expression: "1".into(),
            unit: "mm".into(),
            comment: String::new(),
        }]),
    )
    .unwrap();
    let r = again.refresh_links(&dir);
    assert!(r.notes[0].contains("no longer has it"), "{:?}", r.notes);
    again.make_plain("thickness");
    assert!(again.links().is_empty());
}
